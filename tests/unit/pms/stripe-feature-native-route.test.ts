import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');
const exists = (file: string) =>
  existsSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)));

const stripeRoute =
  'modules/pms/ui/src/routes/api/v1/holdings/[holdingSlug]/pms/stripe-payments/route.ts';
const featureRoute =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/feature-catalogue/route.ts';

describe('PMS stripe-payments POST and feature-catalogue native owner routes', () => {
  it('retires the stripe-payments Next route; feature-catalogue is already native', () => {
    expect(exists(stripeRoute), stripeRoute).toBe(false);
    expect(exists(featureRoute), featureRoute).toBe(false);
    expect(read('modules/pms/server/src/adapters/pms_http.rs')).toContain(
      'PMS_STRIPE_PAYMENT_UNAVAILABLE',
    );
  });

  it('keeps stripe-payments POST fail-closed until the composition create leg is wired', () => {
    expect(read('modules/pms/server/src/adapters/pms_http.rs')).toContain(
      'PMS_STRIPE_PAYMENT_UNAVAILABLE',
    );
    expect(read('platform/composition/src/pms.rs')).toContain(
      'not-yet-wired counter create/process/drain',
    );
    expect(read('platform/composition/src/private_development_api.rs')).not.toContain(
      'pms_stripe_payment_create_router(',
    );
    expect(read('modules/pms/server/src/public/stripe_payment.rs')).toContain(
      'pms_stripe_payment_create_router',
    );
  });

  it('owns stripe-payments POST in the native PMS router with the GET status read beside it', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/stripe-payments"');
    expect(http).toContain('post(create_stripe_payment_command)');
    expect(http).toContain('parse_create_stripe_payment_command');
    expect(http).toContain('PMS_STRIPE_PAYMENT_UNAVAILABLE');
    expect(http).toContain('"guestAccountId"');
    const status = read('modules/pms/server/src/adapters/payment_status_http.rs');
    expect(status).toContain('get(payment_status)');
    expect(read('modules/pms/server/src/public/stripe_payment.rs')).toContain(
      'PgPmsCounterPaymentRepository',
    );
    expect(read('modules/pms/server/src/public/stripe_payment.rs')).toContain(
      'CounterPaymentProvider',
    );
    expect(read('modules/pms/server/src/application/stripe_payment.rs')).toContain(
      'create_counter_payment',
    );
  });

  it('owns feature-catalogue GET+POST with the retained gates and SQL', () => {
    const domain = read('modules/pms/server/src/domain/feature_catalogue.rs');
    expect(domain).toContain('FEATURE_COMPANY_REQUIRED');
    expect(domain).toContain('FEATURE_FUTURE_GATE');
    expect(domain).toContain('FEATURE_ACCEPTANCE_REQUIRED');
    expect(domain).toContain('FEATURE_NOT_FOUND');
    expect(domain).toContain('resolve_feature_state');
    const app = read('modules/pms/server/src/application/feature_catalogue.rs');
    expect(app).toContain('company_feature_catalogue');
    expect(app).toContain('change_company_feature_rollout');
    expect(app).toContain('organization.manage');
    const pg = read('modules/pms/server/src/adapters/feature_catalogue_postgres.rs');
    expect(pg).toContain('FROM company_feature_rollouts WHERE company_id=$1');
    expect(pg).toContain('INSERT INTO company_feature_rollouts');
    expect(pg).toContain('feature.rollout.change');
    const http = read('modules/pms/server/src/adapters/feature_catalogue_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/feature-catalogue"');
    expect(http).toContain('get(catalogue).post(change_rollout)');
    expect(http).toContain('COMMAND_KEY_REQUIRED');
    expect(http).toContain('ORIGIN_FORBIDDEN');
    expect(read('modules/pms/server/src/public/feature_catalogue.rs')).toContain(
      'feature_catalogue_router',
    );
    expect(read('modules/pms/server/src/public/mod.rs')).toContain('pub mod feature_catalogue;');
  });
});
